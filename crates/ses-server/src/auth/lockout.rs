use std::time::Instant;

use ses_ports::{SesError, SesResult};

use super::{Auth, LOCKOUT, MAX_FAILURES};

impl Auth {
    pub(super) fn check_lockout(&self, email: &str) -> SesResult<()> {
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

    pub(super) fn record_failure(&self, email: &str) {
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
