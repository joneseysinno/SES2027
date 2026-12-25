//! Saving a downloaded file where the person can find it, then opening it.

use std::io::Write as _;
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

/// `len` bytes of a picked file from `offset`, without reading the rest.
#[cfg(not(target_arch = "wasm32"))]
pub async fn read_piece(file: &dioxus::html::FileData, offset: u64, len: usize) -> Result<Vec<u8>, String> {
    use std::io::{Read as _, Seek as _, SeekFrom};
    let read = || {
        let mut from = std::fs::File::open(file.path())?;
        from.seek(SeekFrom::Start(offset))?;
        let mut out = Vec::with_capacity(len);
        from.take(len as u64).read_to_end(&mut out)?;
        std::io::Result::Ok(out)
    };
    read().map_err(|e| format!("Could not read {}: {e}", file.name()))
}

/// The browser hands a file over whole.
#[cfg(target_arch = "wasm32")]
pub async fn read_piece(file: &dioxus::html::FileData, offset: u64, len: usize) -> Result<Vec<u8>, String> {
    let all = file.read_bytes().await.map_err(|e| format!("Could not read {}: {e}", file.name()))?;
    let from = (offset as usize).min(all.len());
    Ok(all[from..(from + len).min(all.len())].to_vec())
}

/// Write `bytes` to `Documents/<folder>/<name>` and open it with the default
/// viewer. A file already there under that name may have someone's marks on
/// it, so it is never written over: the same bytes open it as it is, and
/// others are saved as `name (2)`. Returns the path.
pub fn save_and_open(folder: &str, name: &str, bytes: &[u8]) -> Result<PathBuf, String> {
    let dir = documents(folder);
    std::fs::create_dir_all(&dir)
        .map_err(|e| format!("Could not create {}: {e}", dir.display()))?;
    let path = save_beside(&dir, &safe_name(name), bytes)?;
    // Any kind of file can be in the library. One that would run is shown in
    // its folder, for the person to decide.
    open(if is_program(&path) { &dir } else { &path })?;
    Ok(path)
}

/// Opening this file would run it.
fn is_program(path: &Path) -> bool {
    const PROGRAMS: &[&str] = &[
        "app", "appimage", "application", "appref-ms", "bat", "chm", "cmd", "com", "command", "cpl", "desktop", "exe",
        "gadget", "hta", "inf", "jar", "js", "jse", "lnk", "msc", "msi", "msp", "pif", "ps1", "py", "pyw", "reg",
        "run", "scf", "scr", "settingcontent-ms", "sh", "url", "vb", "vbe", "vbs", "ws", "wsf", "wsh",
    ];
    let name = path.to_string_lossy().to_ascii_lowercase();
    // Windows drops dots and spaces at the end of a name.
    let name = name.trim_end_matches(['.', ' ']);
    name.rsplit_once('.').is_some_and(|(_, ext)| PROGRAMS.contains(&ext))
}

/// Save `bytes` in `dir` as `name`, or as the next free `name (2)`.
fn save_beside(dir: &Path, name: &str, bytes: &[u8]) -> Result<PathBuf, String> {
    let (stem, dot, ext) = match name.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() => (stem, ".", ext),
        _ => (name, "", ""),
    };
    for n in 1..10_000 {
        let path = match n {
            1 => dir.join(name),
            _ => dir.join(format!("{stem} ({n}){dot}{ext}")),
        };
        // Also when another program saves the same name at this moment.
        match std::fs::File::create_new(&path) {
            Ok(mut file) => {
                return match file.write_all(bytes) {
                    Ok(()) => Ok(path),
                    Err(e) => {
                        drop(file);
                        let _ = std::fs::remove_file(&path);
                        Err(format!("Could not save {}: {e}", path.display()))
                    }
                };
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                let same_size = std::fs::metadata(&path).is_ok_and(|m| m.len() == bytes.len() as u64);
                if same_size && std::fs::read(&path).is_ok_and(|held| held == bytes) {
                    return Ok(path);
                }
            }
            Err(e) => return Err(format!("Could not save {}: {e}", path.display())),
        }
    }
    Err(format!("{} holds too many files named {name}", dir.display()))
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
    fn a_file_with_someones_marks_is_never_written_over() {
        let dir = std::env::temp_dir().join(format!("ses-files-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let save = |bytes: &[u8]| {
            let path = save_beside(&dir, "plan.v1.pdf", bytes).unwrap();
            path.file_name().unwrap().to_str().unwrap().to_string()
        };
        assert_eq!(save(b"first"), "plan.v1.pdf");
        assert_eq!(save(b"first"), "plan.v1.pdf");
        std::fs::write(dir.join("plan.v1.pdf"), b"first, marked up").unwrap();
        assert_eq!(save(b"first"), "plan.v1 (2).pdf");
        assert_eq!(save(b"first"), "plan.v1 (2).pdf");
        assert_eq!(save(b"third"), "plan.v1 (3).pdf");
        assert_eq!(std::fs::read(dir.join("plan.v1.pdf")).unwrap(), b"first, marked up");
        assert!(save_beside(&dir, "notes", b"a").unwrap().ends_with("notes"));
        assert!(save_beside(&dir, "notes", b"b").unwrap().ends_with("notes (2)"));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_program_is_not_run_by_opening_it() {
        for name in ["setup.exe", "Run.BAT", "invoice.pdf.js", "setup.exe. ."] {
            assert!(is_program(Path::new(name)), "{name}");
        }
        for name in ["plan.pdf", "tower.dwg", "exe", "a.b/notes.txt"] {
            assert!(!is_program(Path::new(name)), "{name}");
        }
    }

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
