//! Non-secret settings: which server to talk to, and per-user UI prefs.

use std::collections::HashMap;
use std::fmt::Display;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

pub const DEFAULT_URL: &str = "http://127.0.0.1:8080";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Settings {
    pub server_url: String,
    /// UI preferences keyed by [`profile_key`].
    #[serde(default)]
    pub profiles: HashMap<String, ProfilePrefs>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            server_url: DEFAULT_URL.to_string(),
            profiles: HashMap::new(),
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ProfilePrefs {
    /// Home dashboard ids the user has turned off. New dashboards stay visible
    /// until explicitly hidden.
    #[serde(default)]
    pub hidden_home_dashboards: Vec<String>,
}

/// One profile per signed-in person on a given server.
pub fn profile_key(server_url: &str, person: impl Display) -> String {
    format!("{}|{person}", normalize_url(server_url))
}

fn normalize_url(url: &str) -> String {
    url.trim().trim_end_matches('/').to_string()
}

fn path() -> Option<PathBuf> {
    let base = std::env::var_os("APPDATA").or_else(|| std::env::var_os("HOME"))?;
    Some(PathBuf::from(base).join("SES").join("settings.json"))
}

/// `SES_URL` overrides the saved value (handy for development).
pub fn load() -> Settings {
    let mut settings = path()
        .and_then(|p| std::fs::read(p).ok())
        .and_then(|bytes| serde_json::from_slice::<Settings>(&bytes).ok())
        .unwrap_or_default();
    if let Ok(url) = std::env::var("SES_URL") {
        if !url.trim().is_empty() {
            settings.server_url = url;
        }
    }
    settings
}

pub fn save(settings: &Settings) {
    let Some(path) = path() else { return };
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if let Ok(bytes) = serde_json::to_vec_pretty(settings) {
        let _ = std::fs::write(path, bytes);
    }
}

/// Update only the server URL, keeping existing profiles.
pub fn save_server_url(server_url: impl Into<String>) {
    let mut settings = load();
    settings.server_url = server_url.into();
    save(&settings);
}

pub fn hidden_home_dashboards(server_url: &str, person: impl Display) -> Vec<String> {
    let settings = load();
    settings
        .profiles
        .get(&profile_key(server_url, person))
        .map(|p| p.hidden_home_dashboards.clone())
        .unwrap_or_default()
}

pub fn set_hidden_home_dashboards(
    server_url: &str,
    person: impl Display,
    hidden: Vec<String>,
) {
    let mut settings = load();
    settings
        .profiles
        .entry(profile_key(server_url, person))
        .or_default()
        .hidden_home_dashboards = hidden;
    save(&settings);
}
