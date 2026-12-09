use argon2::Argon2;
use argon2::password_hash::rand_core::OsRng as PwOsRng;
use argon2::password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD as B64;
use rand::RngCore;
use ses_ports::auth::SetPassword;
use ses_ports::{NodeRef, Op, Role, SesError, SesResult};
use sha2::{Digest, Sha256};

use super::{Auth, Authed, normalize_email};

pub const MIN_PASSWORD_LEN: usize = 10;

impl Auth {
    /// Admins may set anyone's password; everyone may set their own. Other
    /// sessions are signed out so a stolen session does not survive.
    pub fn set_password(&self, actor: &Authed, id: NodeRef, body: SetPassword) -> SesResult<()> {
        let own = actor.principal.person == id;
        if !own && !actor.principal.is_admin() {
            return Err(SesError::Forbidden(
                "Only an administrator can set another person's password.".into(),
            ));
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
        self.graph.apply(vec![Op::put_record(id, &record)?])?;
        self.people.write().insert(id, record);
        self.revoke_sessions(id, own.then_some(actor.session))?;
        Ok(())
    }
}

pub(super) fn clean_name(name: &str) -> SesResult<String> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 120 {
        return Err(SesError::Invalid(
            "Enter a name of up to 120 characters.".into(),
        ));
    }
    Ok(name.to_string())
}

pub(super) fn clean_email(email: &str) -> SesResult<String> {
    let email = normalize_email(email);
    let valid = email.len() <= 200
        && !email.chars().any(char::is_whitespace)
        && email
            .split_once('@')
            .map(|(local, domain)| {
                !local.is_empty()
                    && domain.contains('.')
                    && !domain.starts_with('.')
                    && !domain.ends_with('.')
            })
            .unwrap_or(false);
    if !valid {
        return Err(SesError::Invalid("Enter a valid email address.".into()));
    }
    Ok(email)
}

pub(super) fn clean_roles(mut roles: Vec<Role>) -> SesResult<Vec<Role>> {
    roles.sort();
    roles.dedup();
    if roles.is_empty() {
        return Err(SesError::Invalid(
            "Give the person at least one role.".into(),
        ));
    }
    Ok(roles)
}

pub(super) fn check_password(password: &str) -> SesResult<()> {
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

pub(super) fn hash_password(password: &str) -> SesResult<String> {
    let salt = SaltString::generate(&mut PwOsRng);
    Argon2::default()
        .hash_password(password.as_bytes(), &salt)
        .map(|h| h.to_string())
        .map_err(|e| SesError::Internal(format!("password hashing failed: {e}")))
}

pub(super) fn verify_password(hash: &str, password: &str) -> bool {
    PasswordHash::new(hash)
        .map(|parsed| {
            Argon2::default()
                .verify_password(password.as_bytes(), &parsed)
                .is_ok()
        })
        .unwrap_or(false)
}

pub(super) fn random_token(bytes: usize) -> String {
    let mut buf = vec![0u8; bytes];
    rand::rngs::OsRng.fill_bytes(&mut buf);
    B64.encode(buf)
}

pub(super) fn hash_secret(secret: &str) -> String {
    B64.encode(Sha256::digest(secret.as_bytes()))
}
