//! Saving a downloaded file where the person can find it, then opening it.

use std::path::{Path, PathBuf};

/// `Documents/<folder>`, falling back to the temp directory.
fn documents(folder: &str) -> PathBuf {
    let base = std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from)
        .map(|home| home.join("Documents"))
        .unwrap_or_else(std::env::temp_dir);
    base.join(safe_name(folder))
}

/// A name from the server; keep it to a plain file name.
pub fn safe_name(name: &str) -> String {
    name.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | ' ') {
                c
            } else {
                '_'
            }
        })
        .collect()
}

/// Write `bytes` to `Documents/<folder>/<name>` and open it with the default
/// viewer. Returns the saved path.
pub fn save_and_open(folder: &str, name: &str, bytes: &[u8]) -> Result<PathBuf, String> {
    let dir = documents(folder);
    std::fs::create_dir_all(&dir)
        .map_err(|e| format!("Could not create {}: {e}", dir.display()))?;
    let path = dir.join(safe_name(name));
    std::fs::write(&path, bytes).map_err(|e| format!("Could not save {}: {e}", path.display()))?;
    open(&path)?;
    Ok(path)
}

#[cfg(windows)]
fn open(path: &Path) -> Result<(), String> {
    std::process::Command::new("cmd")
        .args(["/C", "start", ""])
        .arg(path)
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("Saved the file but could not open it: {e}"))
}

#[cfg(not(windows))]
fn open(path: &Path) -> Result<(), String> {
    let opener = if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    std::process::Command::new(opener)
        .arg(path)
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("Saved the file but could not open it: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_names_cannot_escape_the_folder() {
        assert_eq!(safe_name("../../evil name.pdf"), ".._.._evil name.pdf");
        assert_eq!(safe_name("INV-2027-0001.pdf"), "INV-2027-0001.pdf");
        assert_eq!(
            PathBuf::from(safe_name("a/b\\c.pdf")).components().count(),
            1
        );
        assert_eq!(safe_name("SES Invoices"), "SES Invoices");
    }
}
