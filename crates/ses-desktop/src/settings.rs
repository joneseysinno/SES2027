//! What the desktop keeps on this machine: which server to talk to, and where
//! the corner timer sits on its screens (`corner.txt`, ADR 0161).
//!
//! Everything else lives in the graph on the server (ADR 0036). The server
//! URL cannot: the app needs it before it can reach any database. It is kept
//! as a one-line text file, `%APPDATA%\SES\server.url`, never as JSON.
//!
//! Older versions wrote `settings.json` (server URL plus per-person hidden
//! home dashboards). On first start it is converted once: the URL goes to
//! `server.url` and the file is renamed `settings.json.old`, which is only
//! ever read (by [`legacy_hidden_home_dashboards`]) so each person's hidden
//! dashboards can be moved onto their prefs node the next time they sign in.

use std::fmt::Display;
use std::path::PathBuf;

pub const DEFAULT_URL: &str = "http://127.0.0.1:8080";

const URL_FILE: &str = "server.url";
const LEGACY_FILE: &str = "settings.json";
const LEGACY_DONE: &str = "settings.json.old";

fn dir() -> Option<PathBuf> {
    let base = std::env::var_os("APPDATA").or_else(|| std::env::var_os("HOME"))?;
    Some(PathBuf::from(base).join("SES"))
}

/// Where the corner timer sits, in physical pixels: its left side, and its
/// top when it is in the upper half of a screen, otherwise its bottom.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spot {
    pub left: i32,
    pub edge: i32,
    pub upper: bool,
}

impl Spot {
    /// The top of a window this tall.
    pub fn top(self, tall: i32) -> i32 {
        if self.upper { self.edge } else { self.edge - tall }
    }
}

/// Whether the corner timer is shown on this computer, and where. Kept as
/// `shown 1604 bottom 1020`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CornerPlace {
    pub shown: bool,
    pub at: Option<Spot>,
}

const CORNER_FILE: &str = "corner.txt";

pub fn corner() -> Option<CornerPlace> {
    read_corner(&std::fs::read_to_string(dir()?.join(CORNER_FILE)).ok()?)
}

pub fn save_corner(c: CornerPlace) {
    if let Some(d) = dir() {
        let _ = std::fs::create_dir_all(&d);
        let _ = std::fs::write(d.join(CORNER_FILE), write_corner(c));
    }
}

fn read_corner(text: &str) -> Option<CornerPlace> {
    let mut words = text.split_whitespace();
    let shown = match words.next()? {
        "shown" => true,
        "hidden" => false,
        _ => return None,
    };
    let mut spot = || {
        let left = words.next()?.parse().ok()?;
        let upper = match words.next()? {
            "top" => true,
            "bottom" => false,
            _ => return None,
        };
        Some(Spot { left, edge: words.next()?.parse().ok()?, upper })
    };
    Some(CornerPlace { shown, at: spot() })
}

fn write_corner(c: CornerPlace) -> String {
    let at = c
        .at
        .map(|s| format!(" {} {} {}", s.left, if s.upper { "top" } else { "bottom" }, s.edge))
        .unwrap_or_default();
    format!("{}{at}\n", if c.shown { "shown" } else { "hidden" })
}

fn normalize_url(url: &str) -> String {
    url.trim().trim_end_matches('/').to_string()
}

/// The server to talk to. `SES_URL` overrides the saved value (handy for
/// development).
pub fn server_url() -> String {
    if let Ok(url) = std::env::var("SES_URL") {
        if !url.trim().is_empty() {
            return url;
        }
    }
    dir().map(|d| read_url(&d)).unwrap_or_else(|| DEFAULT_URL.to_string())
}

pub fn save_server_url(server_url: impl Into<String>) {
    if let Some(d) = dir() {
        write_url(&d, &server_url.into());
    }
}

fn read_url(dir: &std::path::Path) -> String {
    convert_legacy(dir);
    std::fs::read_to_string(dir.join(URL_FILE))
        .ok()
        .map(|s| normalize_url(&s))
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| DEFAULT_URL.to_string())
}

fn write_url(dir: &std::path::Path, url: &str) {
    let _ = std::fs::create_dir_all(dir);
    let _ = std::fs::write(dir.join(URL_FILE), format!("{}\n", normalize_url(url)));
}

/// One-time: take the server URL out of an old `settings.json` and set the
/// file aside. Safe to call every start; does nothing once converted.
fn convert_legacy(dir: &std::path::Path) {
    let old = dir.join(LEGACY_FILE);
    let Ok(bytes) = std::fs::read(&old) else { return };
    if !dir.join(URL_FILE).exists() {
        if let Some(url) = legacy::read(&bytes).map(|s| s.server_url) {
            write_url(dir, &url);
        }
    }
    let _ = std::fs::rename(&old, dir.join(LEGACY_DONE));
}

/// Hidden home dashboards an older version saved for this person on this
/// server, if any. Read-only: used once to seed the person's prefs node.
pub fn legacy_hidden_home_dashboards(server_url: &str, person: impl Display) -> Option<Vec<String>> {
    let d = dir()?;
    legacy_hidden_in(&d, server_url, person)
}

fn legacy_hidden_in(
    dir: &std::path::Path,
    server_url: &str,
    person: impl Display,
) -> Option<Vec<String>> {
    let bytes = std::fs::read(dir.join(LEGACY_DONE)).ok()?;
    let key = format!("{}|{person}", normalize_url(server_url));
    legacy::read(&bytes)?
        .profiles
        .remove(&key)
        .map(|p| p.hidden_home_dashboards)
}

/// The shape of the old `settings.json`, kept only to read it once.
/// Delete this module once every machine has converted.
mod legacy {
    use std::collections::HashMap;

    use serde::Deserialize;

    #[derive(Deserialize)]
    pub struct Settings {
        pub server_url: String,
        #[serde(default)]
        pub profiles: HashMap<String, Profile>,
    }

    #[derive(Deserialize)]
    pub struct Profile {
        #[serde(default)]
        pub hidden_home_dashboards: Vec<String>,
    }

    pub fn read(bytes: &[u8]) -> Option<Settings> {
        serde_json::from_slice(bytes).ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_corner_timers_place_reads_back() {
        for c in [
            CornerPlace { shown: true, at: Some(Spot { left: -1200, edge: 1020, upper: false }) },
            CornerPlace { shown: true, at: Some(Spot { left: 5, edge: 0, upper: true }) },
            CornerPlace { shown: false, at: None },
        ] {
            assert_eq!(read_corner(&write_corner(c)), Some(c));
        }
        assert_eq!(read_corner("nonsense"), None);
        assert_eq!(read_corner("shown 12"), Some(CornerPlace { shown: true, at: None }));
    }

    #[test]
    fn old_settings_json_converts_once_and_is_never_written_again() {
        let d = tempfile::tempdir().unwrap();
        std::fs::write(
            d.path().join(LEGACY_FILE),
            r#"{"server_url":"http://ses.local:9000/","profiles":{"http://ses.local:9000|1.ab":{"hidden_home_dashboards":["invoices"]}}}"#,
        )
        .unwrap();
        assert_eq!(read_url(d.path()), "http://ses.local:9000");
        assert!(!d.path().join(LEGACY_FILE).exists(), "set aside");
        assert!(d.path().join(LEGACY_DONE).exists());
        assert_eq!(
            std::fs::read_to_string(d.path().join(URL_FILE)).unwrap(),
            "http://ses.local:9000\n"
        );
        assert_eq!(
            legacy_hidden_in(d.path(), "http://ses.local:9000/", "1.ab"),
            Some(vec!["invoices".to_string()])
        );
        assert_eq!(legacy_hidden_in(d.path(), "http://ses.local:9000", "9.9"), None);

        write_url(d.path(), "http://other:8080");
        assert_eq!(read_url(d.path()), "http://other:8080");
    }

    #[test]
    fn no_files_means_the_default_server() {
        let d = tempfile::tempdir().unwrap();
        assert_eq!(read_url(d.path()), DEFAULT_URL);
    }
}
