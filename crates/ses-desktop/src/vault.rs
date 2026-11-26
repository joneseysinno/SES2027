//! The refresh token lives in the OS credential store (Windows Credential
//! Manager), never in a file, so a copied profile folder cannot sign in.

use keyring::Entry;

const SERVICE: &str = "ses-suite";
const ACCOUNT: &str = "refresh-token";

fn entry() -> Option<Entry> {
    Entry::new(SERVICE, ACCOUNT).ok()
}

pub fn load() -> Option<String> {
    entry()?.get_password().ok().filter(|t| !t.is_empty())
}

pub fn save(token: &str) {
    if let Some(entry) = entry() {
        if let Err(e) = entry.set_password(token) {
            eprintln!("could not store the sign-in in the credential manager: {e}");
        }
    }
}

pub fn clear() {
    if let Some(entry) = entry() {
        let _ = entry.delete_credential();
    }
}
