//! People, sessions, and sign-in.
//!
//! People and sessions are nodes in the graph (spaces `person` and `session`).
//! Passwords are Argon2id hashes in the person payload. A sign-in gives the
//! client a short-lived access token (held only in server memory) and a
//! long-lived refresh token (`"<session ref>.<secret>"`). Only a hash of the
//! secret is stored. Every refresh rotates the secret, and presenting a stale
//! secret revokes the whole session because that means the token was copied.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use argon2::password_hash::rand_core::OsRng as PwOsRng;
use argon2::password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString};
use argon2::Argon2;
use base64::engine::general_purpose::URL_SAFE_NO_PAD as B64;
use base64::Engine;
use parking_lot::{Mutex, RwLock};
use rand::RngCore;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;
use ses_ports::auth::{LoginResponse, NewPerson, PersonDto, SetPassword, TokenPair, UpdatePerson};
use ses_ports::{now_ms, spaces, Graph, GraphExt, NodeRef, Op, Principal, Role, SesError, SesResult};

pub const ACCESS_TTL: Duration = Duration::from_secs(15 * 60);
pub const SESSION_TTL_MS: i64 = 30 * 24 * 60 * 60 * 1000;
const MAX_FAILURES: u32 = 5;
const LOCKOUT: Duration = Duration::from_secs(60);
pub const MIN_PASSWORD_LEN: usize = 10;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PersonRecord {
    pub name: String,
    pub email: String,
    pub password_hash: String,
    pub roles: Vec<Role>,
    pub active: bool,
    pub created_ms: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct SessionRecord {
    person: NodeRef,
    secret_hash: String,
    created_ms: i64,
    expires_ms: i64,
    revoked: bool,
}

struct AccessEntry {
    person: NodeRef,
    session: NodeRef,
    expires: Instant,
}

#[derive(Default)]
struct Attempts {
    failures: u32,
    locked_until: Option<Instant>,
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
    graph: Arc<dyn Graph>,
    people: RwLock<HashMap<NodeRef, PersonRecord>>,
    access: Mutex<HashMap<String, AccessEntry>>,
    attempts: Mutex<HashMap<String, Attempts>>,
    /// Serializes every write to people and sessions.
    write: Mutex<()>,
    dummy_hash: String,
    /// Development only: admit every request as the first administrator.
    dev_bypass: bool,
}

impl Auth {
    pub fn new(graph: Arc<dyn Graph>) -> SesResult<Self> {
        let loaded = graph.list_json::<PersonRecord>(spaces::PERSON)?;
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
        };
        auth.purge_dead_sessions()?;
        Ok(auth)
    }

    /// Create the first administrator when the directory is empty.
    pub fn ensure_admin(&self, email: &str, password: Option<String>) -> SesResult<Option<Bootstrap>> {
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

    // ---- sign-in -------------------------------------------------------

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
            tokens: TokenPair {
                access: "dev-bypass".into(),
                refresh: "dev-bypass".into(),
                access_expires_in_secs: ACCESS_TTL.as_secs(),
            },
            principal: principal_of(*id, record),
        })
    }

    pub fn login(&self, email: &str, password: &str) -> SesResult<LoginResponse> {
        let email = normalize_email(email);
        self.check_lockout(&email)?;

        let found = self
            .people
            .read()
            .iter()
            .find(|(_, p)| p.email == email)
            .map(|(id, p)| (*id, p.clone()));
        let hash = found.as_ref().map(|(_, p)| p.password_hash.as_str()).unwrap_or(&self.dummy_hash);
        let ok = verify_password(hash, password);

        let person = match found {
            Some((id, record)) if ok && record.active => (id, record),
            _ => {
                self.record_failure(&email);
                return Err(SesError::Unauthorized("Incorrect email or password.".into()));
            }
        };
        self.attempts.lock().remove(&email);

        let _w = self.write.lock();
        let node = self.graph.alloc_node(spaces::SESSION)?;
        let secret = random_token(32);
        let now = now_ms();
        let record = SessionRecord {
            person: person.0,
            secret_hash: hash_secret(&secret),
            created_ms: now,
            expires_ms: now + SESSION_TTL_MS,
            revoked: false,
        };
        self.graph.apply(vec![Op::put_json(node, &record)?])?;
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
        let mut record: SessionRecord = self.graph.get_json(&session)?.ok_or_else(invalid)?;
        if record.revoked || record.expires_ms <= now_ms() {
            return Err(invalid());
        }
        let active = self.people.read().get(&record.person).map(|p| p.active).unwrap_or(false);
        if !active {
            return Err(invalid());
        }
        let presented = hash_secret(secret);
        if !bool::from(presented.as_bytes().ct_eq(record.secret_hash.as_bytes())) {
            // A rotated-out secret was replayed: assume it leaked.
            record.revoked = true;
            self.graph.apply(vec![Op::put_json(session, &record)?])?;
            self.drop_access_for_sessions(&[session]);
            tracing::warn!(%session, "stale refresh token presented; session revoked");
            return Err(invalid());
        }

        let fresh = random_token(32);
        record.secret_hash = hash_secret(&fresh);
        record.expires_ms = now_ms() + SESSION_TTL_MS;
        self.graph.apply(vec![Op::put_json(session, &record)?])?;
        Ok(self.issue(record.person, session, &fresh))
    }

    pub fn logout(&self, session: NodeRef) -> SesResult<()> {
        let _w = self.write.lock();
        if let Some(mut record) = self.graph.get_json::<SessionRecord>(&session)? {
            record.revoked = true;
            self.graph.apply(vec![Op::put_json(session, &record)?])?;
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

    // ---- directory -----------------------------------------------------

    pub fn list_people(&self, actor: &Principal) -> Vec<PersonDto> {
        let mut out: Vec<PersonDto> = self
            .people
            .read()
            .iter()
            .filter(|(_, p)| p.active || actor.is_admin())
            .map(|(id, p)| dto_of(*id, p))
            .collect();
        out.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()).then(a.id.cmp(&b.id)));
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
            return Err(SesError::Conflict("Someone already uses that email.".into()));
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
        self.graph.apply(vec![Op::put_json(node, &record)?])?;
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
            return Err(SesError::Conflict("At least one active administrator is required.".into()));
        }

        self.graph.apply(vec![Op::put_json(id, &record)?])?;
        let dto = dto_of(id, &record);
        self.people.write().insert(id, record.clone());
        if was_active && !record.active {
            self.revoke_sessions(id, None)?;
        }
        Ok(dto)
    }

    /// Admins may set anyone's password; everyone may set their own. Other
    /// sessions are signed out so a stolen session does not survive.
    pub fn set_password(&self, actor: &Authed, id: NodeRef, body: SetPassword) -> SesResult<()> {
        let own = actor.principal.person == id;
        if !own && !actor.principal.is_admin() {
            return Err(SesError::Forbidden("Only an administrator can set another person's password.".into()));
        }
        check_password(&body.password)?;
        let password_hash = hash_password(&body.password)?;

        let _w = self.write.lock();
        let mut record = self
            .people
            .read()
            .get(&id)
            .cloned()
            .ok_or_else(|| SesError::NotFound("That person does not exist.".into()))?;
        record.password_hash = password_hash;
        self.graph.apply(vec![Op::put_json(id, &record)?])?;
        self.people.write().insert(id, record);
        self.revoke_sessions(id, own.then_some(actor.session))?;
        Ok(())
    }

    // ---- internals -----------------------------------------------------

    fn issue(&self, person: NodeRef, session: NodeRef, secret: &str) -> TokenPair {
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

    fn drop_access_for_sessions(&self, sessions: &[NodeRef]) {
        self.access.lock().retain(|_, e| !sessions.contains(&e.session));
    }

    /// Caller holds the write lock.
    fn revoke_sessions(&self, person: NodeRef, except: Option<NodeRef>) -> SesResult<()> {
        let mut ops = Vec::new();
        let mut revoked = Vec::new();
        for (node, mut record) in self.graph.list_json::<SessionRecord>(spaces::SESSION)? {
            if record.person == person && !record.revoked && Some(node) != except {
                record.revoked = true;
                ops.push(Op::put_json(node, &record)?);
                revoked.push(node);
            }
        }
        if !ops.is_empty() {
            self.graph.apply(ops)?;
        }
        self.drop_access_for_sessions(&revoked);
        Ok(())
    }

    fn purge_dead_sessions(&self) -> SesResult<()> {
        let now = now_ms();
        let dead: Vec<Op> = self
            .graph
            .list_json::<SessionRecord>(spaces::SESSION)?
            .into_iter()
            .filter(|(_, s)| s.revoked || s.expires_ms <= now)
            .map(|(node, _)| Op::Delete { node })
            .collect();
        if !dead.is_empty() {
            tracing::info!(count = dead.len(), "removing expired sessions");
            self.graph.apply(dead)?;
        }
        Ok(())
    }

    fn check_lockout(&self, email: &str) -> SesResult<()> {
        let mut attempts = self.attempts.lock();
        if let Some(a) = attempts.get_mut(email) {
            if let Some(until) = a.locked_until {
                if until > Instant::now() {
                    return Err(SesError::Unauthorized(
                        "Too many failed attempts. Wait a minute and try again.".into(),
                    ));
                }
                a.locked_until = None;
                a.failures = 0;
            }
        }
        Ok(())
    }

    fn record_failure(&self, email: &str) {
        let mut attempts = self.attempts.lock();
        if attempts.len() > 2000 {
            let now = Instant::now();
            attempts.retain(|_, a| a.locked_until.map(|u| u > now).unwrap_or(false));
        }
        let a = attempts.entry(email.to_string()).or_default();
        a.failures += 1;
        if a.failures >= MAX_FAILURES {
            a.locked_until = Some(Instant::now() + LOCKOUT);
        }
    }
}

impl ses_ports::PersonDirectory for Auth {
    fn display_name(&self, person: &NodeRef) -> Option<String> {
        self.people.read().get(person).map(|p| p.name.clone())
    }
}

// ---- helpers ---------------------------------------------------------------

fn principal_of(id: NodeRef, p: &PersonRecord) -> Principal {
    Principal {
        person: id,
        name: p.name.clone(),
        email: p.email.clone(),
        roles: p.roles.clone(),
    }
}

fn dto_of(id: NodeRef, p: &PersonRecord) -> PersonDto {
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

fn clean_name(name: &str) -> SesResult<String> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 120 {
        return Err(SesError::Invalid("Enter a name of up to 120 characters.".into()));
    }
    Ok(name.to_string())
}

fn clean_email(email: &str) -> SesResult<String> {
    let email = normalize_email(email);
    let valid = email.len() <= 200
        && !email.chars().any(char::is_whitespace)
        && email
            .split_once('@')
            .map(|(local, domain)| !local.is_empty() && domain.contains('.') && !domain.starts_with('.') && !domain.ends_with('.'))
            .unwrap_or(false);
    if !valid {
        return Err(SesError::Invalid("Enter a valid email address.".into()));
    }
    Ok(email)
}

fn clean_roles(mut roles: Vec<Role>) -> SesResult<Vec<Role>> {
    roles.sort();
    roles.dedup();
    if roles.is_empty() {
        return Err(SesError::Invalid("Give the person at least one role.".into()));
    }
    Ok(roles)
}

fn check_password(password: &str) -> SesResult<()> {
    if password.chars().count() < MIN_PASSWORD_LEN {
        return Err(SesError::Invalid(format!(
            "Use a password of at least {MIN_PASSWORD_LEN} characters."
        )));
    }
    if password.len() > 256 {
        return Err(SesError::Invalid("That password is too long.".into()));
    }
    Ok(())
}

fn hash_password(password: &str) -> SesResult<String> {
    let salt = SaltString::generate(&mut PwOsRng);
    Argon2::default()
        .hash_password(password.as_bytes(), &salt)
        .map(|h| h.to_string())
        .map_err(|e| SesError::Internal(format!("password hashing failed: {e}")))
}

fn verify_password(hash: &str, password: &str) -> bool {
    PasswordHash::new(hash)
        .map(|parsed| Argon2::default().verify_password(password.as_bytes(), &parsed).is_ok())
        .unwrap_or(false)
}

fn random_token(bytes: usize) -> String {
    let mut buf = vec![0u8; bytes];
    rand::rngs::OsRng.fill_bytes(&mut buf);
    B64.encode(buf)
}

fn hash_secret(secret: &str) -> String {
    B64.encode(Sha256::digest(secret.as_bytes()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use ses_graph::GraphDb;

    fn setup() -> (Auth, tempfile::TempDir) {
        let dir = tempfile::tempdir().unwrap();
        let graph = Arc::new(GraphDb::open(dir.path()).unwrap());
        graph.declare(&[spaces::PERSON, spaces::SESSION]).unwrap();
        let auth = Auth::new(graph).unwrap();
        auth.ensure_admin("Admin@Example.com", Some("correct horse battery".into())).unwrap();
        (auth, dir)
    }

    fn new_person(email: &str, roles: Vec<Role>) -> NewPerson {
        NewPerson {
            name: "Pat".into(),
            email: email.into(),
            password: "a long enough password".into(),
            roles,
        }
    }

    #[test]
    fn login_issues_tokens_and_authenticates() {
        let (auth, _d) = setup();
        let login = auth.login(" admin@example.com ", "correct horse battery").unwrap();
        assert!(login.principal.is_admin());
        let who = auth.authenticate(&login.tokens.access).unwrap();
        assert_eq!(who.principal.email, "admin@example.com");
        assert!(auth.authenticate("nonsense").is_none());
    }

    #[test]
    fn wrong_password_and_unknown_email_look_the_same_then_lock_out() {
        let (auth, _d) = setup();
        let a = auth.login("admin@example.com", "nope nope nope").unwrap_err();
        let b = auth.login("ghost@example.com", "nope nope nope").unwrap_err();
        assert_eq!(a, b);
        for _ in 0..MAX_FAILURES {
            let _ = auth.login("admin@example.com", "bad bad bad bad");
        }
        let locked = auth.login("admin@example.com", "correct horse battery").unwrap_err();
        assert!(locked.message().contains("Too many"));
    }

    #[test]
    fn refresh_rotates_and_replay_revokes_the_session() {
        let (auth, _d) = setup();
        let first = auth.login("admin@example.com", "correct horse battery").unwrap().tokens;
        let second = auth.refresh(&first.refresh).unwrap();
        assert_ne!(first.refresh, second.refresh);
        assert!(auth.authenticate(&second.access).is_some());

        // Replaying the old token fails and kills the session, even for the new token.
        assert!(auth.refresh(&first.refresh).is_err());
        assert!(auth.refresh(&second.refresh).is_err());
        assert!(auth.authenticate(&second.access).is_none());
    }

    #[test]
    fn malformed_refresh_tokens_are_rejected() {
        let (auth, _d) = setup();
        for bad in ["", "abc", "x.y", "9.0000000000000a.secret", "2.00000000000001.secret"] {
            assert!(matches!(auth.refresh(bad), Err(SesError::Unauthorized(_))), "{bad}");
        }
    }

    #[test]
    fn logout_ends_the_session() {
        let (auth, _d) = setup();
        let login = auth.login("admin@example.com", "correct horse battery").unwrap();
        let who = auth.authenticate(&login.tokens.access).unwrap();
        auth.logout(who.session).unwrap();
        assert!(auth.authenticate(&login.tokens.access).is_none());
        assert!(auth.refresh(&login.tokens.refresh).is_err());
    }

    #[test]
    fn people_validation_and_uniqueness() {
        let (auth, _d) = setup();
        auth.create_person(new_person("pat@example.com", vec![Role::Engineer])).unwrap();
        assert!(matches!(
            auth.create_person(new_person("PAT@example.com", vec![Role::Drafter])),
            Err(SesError::Conflict(_))
        ));
        assert!(matches!(auth.create_person(new_person("not-an-email", vec![Role::Drafter])), Err(SesError::Invalid(_))));
        assert!(matches!(auth.create_person(new_person("x@y.com", vec![])), Err(SesError::Invalid(_))));
        let mut short = new_person("x@y.com", vec![Role::Drafter]);
        short.password = "short".into();
        assert!(matches!(auth.create_person(short), Err(SesError::Invalid(_))));
    }

    #[test]
    fn deactivating_signs_the_person_out_and_the_last_admin_is_protected() {
        let (auth, _d) = setup();
        let pat = auth.create_person(new_person("pat@example.com", vec![Role::Engineer])).unwrap();
        let login = auth.login("pat@example.com", "a long enough password").unwrap();
        auth.update_person(pat.id, UpdatePerson { active: Some(false), ..Default::default() }).unwrap();
        assert!(auth.authenticate(&login.tokens.access).is_none());
        assert!(auth.refresh(&login.tokens.refresh).is_err());
        assert!(auth.login("pat@example.com", "a long enough password").is_err());

        let admin = auth.login("admin@example.com", "correct horse battery").unwrap().principal;
        let blocked = auth
            .update_person(admin.person, UpdatePerson { active: Some(false), ..Default::default() })
            .unwrap_err();
        assert!(matches!(blocked, SesError::Conflict(_)));
        let blocked = auth
            .update_person(admin.person, UpdatePerson { roles: Some(vec![Role::Engineer]), ..Default::default() })
            .unwrap_err();
        assert!(matches!(blocked, SesError::Conflict(_)));
    }

    #[test]
    fn role_changes_apply_to_the_next_request() {
        let (auth, _d) = setup();
        let pat = auth.create_person(new_person("pat@example.com", vec![Role::Drafter])).unwrap();
        let login = auth.login("pat@example.com", "a long enough password").unwrap();
        assert!(!auth.authenticate(&login.tokens.access).unwrap().principal.can_create_projects());
        auth.update_person(pat.id, UpdatePerson { roles: Some(vec![Role::Engineer, Role::Engineer]), ..Default::default() }).unwrap();
        let who = auth.authenticate(&login.tokens.access).unwrap();
        assert_eq!(who.principal.roles, vec![Role::Engineer]);
    }

    #[test]
    fn password_changes_keep_only_the_current_session_for_self() {
        let (auth, _d) = setup();
        let pat = auth.create_person(new_person("pat@example.com", vec![Role::Drafter])).unwrap();
        let one = auth.login("pat@example.com", "a long enough password").unwrap();
        let two = auth.login("pat@example.com", "a long enough password").unwrap();
        let actor = auth.authenticate(&one.tokens.access).unwrap();

        auth.set_password(&actor, pat.id, SetPassword { password: "brand new password".into() }).unwrap();
        assert!(auth.authenticate(&one.tokens.access).is_some());
        assert!(auth.authenticate(&two.tokens.access).is_none());
        assert!(auth.login("pat@example.com", "a long enough password").is_err());
        assert!(auth.login("pat@example.com", "brand new password").is_ok());

        // Not allowed to change someone else's password without admin.
        let admin = auth.login("admin@example.com", "correct horse battery").unwrap().principal;
        let err = auth.set_password(&actor, admin.person, SetPassword { password: "hijack hijack".into() }).unwrap_err();
        assert!(matches!(err, SesError::Forbidden(_)));
    }

    #[test]
    fn directory_survives_a_restart() {
        let dir = tempfile::tempdir().unwrap();
        {
            let graph = Arc::new(GraphDb::open(dir.path()).unwrap());
            graph.declare(&[spaces::PERSON, spaces::SESSION]).unwrap();
            let auth = Auth::new(graph).unwrap();
            let boot = auth.ensure_admin("a@b.co", None).unwrap().unwrap();
            assert!(boot.generated_password.is_some());
        }
        let graph = Arc::new(GraphDb::open(dir.path()).unwrap());
        graph.declare(&[spaces::PERSON, spaces::SESSION]).unwrap();
        let auth = Auth::new(graph).unwrap();
        assert!(auth.ensure_admin("a@b.co", None).unwrap().is_none());
        assert_eq!(auth.list_people(&Principal { person: NodeRef::new(1, 1), name: String::new(), email: String::new(), roles: vec![Role::Admin] }).len(), 1);
    }
}
