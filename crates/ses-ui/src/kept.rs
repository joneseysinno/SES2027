//! Work kept on this computer until the server confirms it (ADR 0199).
//! One small file an item, so two SES windows never write over each other.
//! In a browser there is no such folder and [`Kept::open`] answers `None`.

use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use crate::files::safe_name;

#[derive(Clone, Debug, PartialEq)]
pub struct Kept {
    dir: PathBuf,
}

impl Kept {
    /// The folder `parts` names, beside the app's other settings
    /// (`%APPDATA%\SES`).
    pub fn open(parts: &[&str]) -> Option<Self> {
        let base = std::env::var_os("APPDATA").or_else(|| std::env::var_os("HOME"))?;
        Self::at(&PathBuf::from(base).join("SES"), parts)
    }

    fn at(base: &Path, parts: &[&str]) -> Option<Self> {
        let dir = parts.iter().fold(base.to_path_buf(), |d, p| d.join(safe_name(p)));
        fs::create_dir_all(&dir).ok()?;
        Some(Self { dir })
    }

    /// Every whole item, in the order of their names. One cut short by a
    /// power failure was never renamed into place, so it is not here.
    pub fn all(&self) -> Vec<(String, Vec<u8>)> {
        let mut out: Vec<(String, Vec<u8>)> = fs::read_dir(&self.dir)
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|f| {
                let name = f.file_name().into_string().ok()?;
                let name = name.strip_suffix(".item")?.to_string();
                Some((name, fs::read(f.path()).ok()?))
            })
            .collect();
        out.sort();
        out
    }

    /// On disk, not just handed to the system, when this returns.
    pub fn put(&self, name: &str, bytes: &[u8]) -> io::Result<()> {
        let part = self.dir.join(format!("{}.part", safe_name(name)));
        let mut f = fs::File::create(&part)?;
        f.write_all(bytes)?;
        f.sync_all()?;
        fs::rename(part, self.path(name))
    }

    pub fn remove(&self, name: &str) {
        let _ = fs::remove_file(self.path(name));
    }

    fn path(&self, name: &str) -> PathBuf {
        self.dir.join(format!("{}.item", safe_name(name)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn items_come_back_in_order_and_half_written_ones_do_not() {
        let base = std::env::temp_dir().join(format!("ses-kept-{}", std::process::id()));
        let k = Kept::at(&base, &["unsent", "http://office:8080", "1:2"]).unwrap();
        k.put("002", b"b").unwrap();
        k.put("001", b"a").unwrap();
        fs::write(k.dir.join("003.part"), b"hal").unwrap();
        let again = Kept::at(&base, &["unsent", "http://office:8080", "1:2"]).unwrap();
        assert_eq!(again.all(), [("001".to_string(), b"a".to_vec()), ("002".to_string(), b"b".to_vec())]);
        again.remove("001");
        assert_eq!(k.all().len(), 1);
        fs::remove_dir_all(base).unwrap();
    }
}
