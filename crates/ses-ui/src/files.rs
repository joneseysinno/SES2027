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
    read_at(&file.path(), offset, len).map_err(|e| format!("Could not read {}: {e}", file.name()))
}

fn read_at(path: &Path, offset: u64, len: usize) -> std::io::Result<Vec<u8>> {
    use std::io::{Read as _, Seek as _, SeekFrom};
    let mut from = std::fs::File::open(path)?;
    from.seek(SeekFrom::Start(offset))?;
    let mut out = Vec::with_capacity(len);
    from.take(len as u64).read_to_end(&mut out)?;
    Ok(out)
}

/// `len` bytes of a file on this computer, from `offset`.
pub fn read_path(path: &Path, offset: u64, len: usize) -> Result<Vec<u8>, String> {
    read_at(path, offset, len).map_err(|e| format!("Could not read {}: {e}", path.display()))
}

/// How large a file is and when it was last written, in Unix milliseconds.
/// `None`: it is not there.
pub fn look(path: &Path) -> Option<(u64, i64)> {
    let about = std::fs::metadata(path).ok()?;
    let at = about.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?;
    Some((about.len(), at.as_millis() as i64))
}

/// The browser hands a file over whole.
#[cfg(target_arch = "wasm32")]
pub async fn read_piece(file: &dioxus::html::FileData, offset: u64, len: usize) -> Result<Vec<u8>, String> {
    let all = file.read_bytes().await.map_err(|e| format!("Could not read {}: {e}", file.name()))?;
    let from = (offset as usize).min(all.len());
    Ok(all[from..(from + len).min(all.len())].to_vec())
}

/// A file a person dropped or picked, also one deep in a folder they dropped.
#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    pub name: String,
    pub size: u64,
    /// The dropped folder it was in and those below, with `/` between. Blank:
    /// the file itself was dropped.
    pub folder: String,
    #[cfg(not(target_arch = "wasm32"))]
    path: PathBuf,
    #[cfg(target_arch = "wasm32")]
    file: dioxus::html::FileData,
}

/// The most files taken from one drop. More is a whole drive, let go by mistake.
const MOST_FOUND: usize = 5_000;

impl Found {
    /// `len` bytes from `offset`, without reading the rest.
    #[cfg(not(target_arch = "wasm32"))]
    pub async fn read(&self, offset: u64, len: usize) -> Result<Vec<u8>, String> {
        read_at(&self.path, offset, len).map_err(|e| format!("Could not read it: {e}"))
    }

    #[cfg(target_arch = "wasm32")]
    pub async fn read(&self, offset: u64, len: usize) -> Result<Vec<u8>, String> {
        read_piece(&self.file, offset, len).await
    }
}

/// Every file among `dropped`, with those in folders. Leaves out what Windows,
/// macOS and Office keep for themselves. The second answer says what could not
/// be looked into.
#[cfg(not(target_arch = "wasm32"))]
pub fn found(dropped: &[dioxus::html::FileData]) -> Result<(Vec<Found>, Vec<String>), String> {
    let paths: Vec<PathBuf> = dropped.iter().map(|f| f.path()).collect();
    found_at(&paths)
}

/// One file by where it is.
#[cfg(not(target_arch = "wasm32"))]
pub fn found_in(path: &Path) -> Option<Found> {
    found_at(&[path.to_path_buf()]).ok()?.0.pop()
}

/// The browser hands over files alone.
#[cfg(target_arch = "wasm32")]
pub fn found(dropped: &[dioxus::html::FileData]) -> Result<(Vec<Found>, Vec<String>), String> {
    let one = |f: &dioxus::html::FileData| Found { name: f.name(), size: f.size(), folder: String::new(), file: f.clone() };
    Ok((dropped.iter().map(one).collect(), Vec::new()))
}

fn found_at(paths: &[PathBuf]) -> Result<(Vec<Found>, Vec<String>), String> {
    let (mut out, mut missed) = (Vec::new(), Vec::new());
    let mut left: Vec<(PathBuf, String)> = paths.iter().rev().map(|p| (p.clone(), String::new())).collect();
    while let Some((path, folder)) = left.pop() {
        let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        // A link among the dropped things is followed. One inside a folder
        // could lead round in a circle, and is left out below.
        let about = match std::fs::metadata(&path) {
            Ok(about) => about,
            Err(e) => {
                missed.push(format!("{name}: {e}"));
                continue;
            }
        };
        if !about.is_dir() {
            out.push(Found { name, size: about.len(), folder, path });
            if out.len() > MOST_FOUND {
                return Err(format!("That is more than {MOST_FOUND} files. Drop a smaller folder."));
            }
            continue;
        }
        let folder = if folder.is_empty() { name } else { format!("{folder}/{name}") };
        let entries = std::fs::read_dir(&path).and_then(|all| all.collect::<Result<Vec<_>, _>>());
        let mut inside = match entries {
            Ok(entries) => entries,
            Err(e) => {
                missed.push(format!("{folder}: {e}"));
                continue;
            }
        };
        inside.retain(|e| !left_alone(&e.file_name().to_string_lossy()) && !e.file_type().is_ok_and(|t| t.is_symlink()));
        inside.sort_by_key(|e| std::cmp::Reverse(e.file_name()));
        left.extend(inside.into_iter().map(|e| (e.path(), folder.clone())));
    }
    Ok((out, missed))
}

/// A file in a folder that nobody put there on purpose.
fn left_alone(name: &str) -> bool {
    let name = name.to_lowercase();
    name.starts_with('.') || name.starts_with("~$") || matches!(name.as_str(), "thumbs.db" | "desktop.ini")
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
    open_file(&path)?;
    Ok(path)
}

/// Write files that belong together to a new folder `Documents/<folder>/<name>`,
/// each at its own place in it, and open the first. A folder that holds these
/// very files is used as it is; one where any was changed is left alone, and
/// `name (2)` is made. Returns the path of the first.
pub fn save_set_and_open(folder: &str, name: &str, files: &[(String, Vec<u8>)]) -> Result<PathBuf, String> {
    let path = save_set(&documents(folder), &safe_name(name), files, true)?.1;
    open_file(&path)?;
    Ok(path)
}

/// Open a file in its program. Any kind of file can be in the library: one
/// that would run is shown in its folder, for the person to decide.
pub fn open_file(path: &Path) -> Result<(), String> {
    open(if is_program(path) { path.parent().unwrap_or(path) } else { path })
}

/// Write files that someone is about to change to a folder that only they are
/// in, below `Documents/SES Files/Editing`. Returns the folder.
pub fn place_to_edit(name: &str, files: &[(String, Vec<u8>)]) -> Result<PathBuf, String> {
    let name = safe_name(name);
    // Windows drops these at the end of a name.
    let name = name.trim_end_matches(['.', ' ']);
    let base = documents("SES Files").join("Editing");
    Ok(save_set(&base, if name.is_empty() { "File" } else { name }, files, false)?.0)
}

/// Remove these files from `dir`, and the folders that are empty then. What
/// else is in there stays, and so does a file that is open on Windows.
pub fn clear_away<'a>(dir: &Path, places: impl Iterator<Item = &'a str>) {
    for place in places.filter_map(place_in_set) {
        let _ = std::fs::remove_file(dir.join(&place));
        // The last of these is `dir` itself.
        for up in place.ancestors().skip(1) {
            if std::fs::remove_dir(dir.join(up)).is_err() {
                break;
            }
        }
    }
}

/// The folder and the first file. `again`: a folder that holds these very
/// files is used as it is.
fn save_set(base: &Path, name: &str, files: &[(String, Vec<u8>)], again: bool) -> Result<(PathBuf, PathBuf), String> {
    let mut places = Vec::with_capacity(files.len());
    for (path, bytes) in files {
        places.push((place_in_set(path).ok_or_else(|| format!("\"{path}\" is not a place for a file"))?, bytes));
    }
    let (main, _) = places.first().ok_or("There are no files to open")?;
    std::fs::create_dir_all(base).map_err(|e| format!("Could not create {}: {e}", base.display()))?;
    for n in 1..10_000 {
        let dir = base.join(if n == 1 { name.to_string() } else { format!("{name} ({n})") });
        match std::fs::create_dir(&dir) {
            Ok(()) => {
                let write = |(place, bytes): &(PathBuf, &Vec<u8>)| {
                    let to = dir.join(place);
                    std::fs::create_dir_all(to.parent().unwrap_or(&dir))?;
                    std::fs::File::create_new(&to)?.write_all(bytes)
                };
                return match places.iter().try_for_each(write) {
                    Ok(()) => Ok((dir.clone(), dir.join(main))),
                    Err(e) => {
                        let _ = std::fs::remove_dir_all(&dir);
                        Err(format!("Could not save {}: {e}", dir.display()))
                    }
                };
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                if again && places.iter().all(|(place, bytes)| std::fs::read(dir.join(place)).is_ok_and(|held| held == **bytes)) {
                    return Ok((dir.clone(), dir.join(main)));
                }
            }
            Err(e) => return Err(format!("Could not create {}: {e}", dir.display())),
        }
    }
    Err(format!("{} holds too many folders named {name}", base.display()))
}

/// A path from the server that can only lead down. Names stay as they are:
/// a drawing finds its references by them.
fn place_in_set(path: &str) -> Option<PathBuf> {
    let fine = |part: &str| {
        !part.is_empty()
            && !part.ends_with(['.', ' '])
            && !part.chars().any(|c| c.is_control() || matches!(c, '\\' | '<' | '>' | ':' | '"' | '|' | '?' | '*'))
    };
    path.split('/').all(fine).then(|| path.split('/').collect())
}

/// Where picked files sit seen from the folder that holds them all, with `/`
/// between. Files with no folder in common keep their names alone.
#[cfg(not(target_arch = "wasm32"))]
pub fn places_of(files: &[dioxus::html::FileData]) -> Vec<String> {
    let paths: Vec<PathBuf> = files.iter().map(|f| f.path()).collect();
    places(&paths)
}

/// The browser gives names alone.
#[cfg(target_arch = "wasm32")]
pub fn places_of(files: &[dioxus::html::FileData]) -> Vec<String> {
    files.iter().map(|f| f.name()).collect()
}

fn places(paths: &[PathBuf]) -> Vec<String> {
    let name = |p: &PathBuf| p.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let mut common = paths.first().and_then(|p| p.parent()).map(Path::to_path_buf);
    for path in paths {
        while let Some(dir) = common.clone().filter(|dir| !path.starts_with(dir)) {
            common = dir.parent().map(Path::to_path_buf);
        }
    }
    let Some(common) = common.filter(|dir| !dir.as_os_str().is_empty()) else { return paths.iter().map(name).collect() };
    let below = |p: &PathBuf| {
        let parts = p.strip_prefix(&common).ok()?.components();
        Some(parts.map(|c| c.as_os_str().to_string_lossy().into_owned()).collect::<Vec<_>>().join("/"))
    };
    paths.iter().map(|p| below(p).unwrap_or_else(|| name(p))).collect()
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
    fn a_set_keeps_its_folders_and_a_changed_one_is_left_alone() {
        let base = std::env::temp_dir().join(format!("ses-set-{}", std::process::id()));
        let set = [("Plans/S-1.dwg".to_string(), b"main".to_vec()), ("Refs/Gitter \u{e4}.dwg".to_string(), b"grid".to_vec())];
        let save = |set: &[(String, Vec<u8>)]| save_set(&base, "S-1 - A", set, true).map(|(_, main)| main);
        assert_eq!(save(&set).unwrap(), base.join("S-1 - A/Plans/S-1.dwg"));
        assert_eq!(std::fs::read(base.join("S-1 - A/Refs/Gitter \u{e4}.dwg")).unwrap(), b"grid");
        assert_eq!(save(&set).unwrap(), base.join("S-1 - A/Plans/S-1.dwg"));
        std::fs::write(base.join("S-1 - A/Plans/S-1.dwg"), b"my work").unwrap();
        assert_eq!(save(&set).unwrap(), base.join("S-1 - A (2)/Plans/S-1.dwg"));
        assert_eq!(std::fs::read(base.join("S-1 - A/Plans/S-1.dwg")).unwrap(), b"my work");
        for bad in ["../x.dwg", "/etc/x", "a//b", "C:/x", "a\\..\\b", ""] {
            assert!(save(&[(bad.to_string(), vec![1])]).is_err(), "{bad}");
        }
        // To be edited, it is never a folder that was there.
        let (mine, main) = save_set(&base, "S-1 - A", &set, false).unwrap();
        assert_eq!(main, base.join("S-1 - A (3)/Plans/S-1.dwg"));
        let places = || set.iter().map(|(path, _)| path.as_str());
        std::fs::write(mine.join("Refs/plot.log"), b"x").unwrap();
        clear_away(&mine, places());
        assert!(!mine.join("Plans").exists() && mine.join("Refs/plot.log").exists());
        std::fs::remove_file(mine.join("Refs/plot.log")).unwrap();
        clear_away(&base.join("S-1 - A (2)"), places());
        assert!(!base.join("S-1 - A (2)").exists() && base.join("S-1 - A").exists());
        std::fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn a_dropped_folder_gives_its_files_and_where_they_were() {
        let dir = std::env::temp_dir().join(format!("ses-found-{}", std::process::id()));
        let job = dir.join("Job");
        std::fs::create_dir_all(job.join("Vendor/Simpson")).unwrap();
        std::fs::create_dir_all(job.join("Empty")).unwrap();
        for file in ["plan.pdf", "Vendor/Simpson/cat.pdf", "Vendor/~$list.xlsx", "Vendor/Thumbs.db", ".DS_Store"] {
            std::fs::write(job.join(file), b"1234").unwrap();
        }
        std::fs::write(dir.join("alone.txt"), b"12").unwrap();
        let (all, missed) = found_at(&[job, dir.join("alone.txt"), dir.join("gone.txt")]).unwrap();
        let got: Vec<_> = all.iter().map(|f| (f.folder.as_str(), f.name.as_str(), f.size)).collect();
        assert_eq!(got, [("Job/Vendor/Simpson", "cat.pdf", 4), ("Job", "plan.pdf", 4), ("", "alone.txt", 2)]);
        assert_eq!(missed.len(), 1);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn picked_files_sit_as_they_did_on_the_disk() {
        let at = |paths: &[&str]| places(&paths.iter().map(PathBuf::from).collect::<Vec<_>>());
        assert_eq!(at(&["/job/Plans/S-1.dwg", "/job/Refs/a/grid.dwg"]), ["Plans/S-1.dwg", "Refs/a/grid.dwg"]);
        assert_eq!(at(&["/job/S-1.dwg", "/job/grid.dwg"]), ["S-1.dwg", "grid.dwg"]);
        assert_eq!(at(&["/job/S-1.dwg", "/job/Refs/grid.dwg"]), ["S-1.dwg", "Refs/grid.dwg"]);
        assert_eq!(at(&["S-1.dwg", "/x/grid.dwg"]), ["S-1.dwg", "grid.dwg"]);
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
