//! `ses-server migrate`: the one-time move of JSON records into graph-native
//! records (ADR 0036), with the old database kept as a backup.
//!
//! 1. Replay `<data>/ledger` into `<data>/ledger.next`, converting every
//!    JSON revision of a space that has a converter (`crate::converters`).
//! 2. Verify the copy against the original: same live nodes and versions,
//!    same relationships, no JSON left in converted spaces, every other
//!    payload byte-for-byte the same. Any difference stops here and the old
//!    ledger stays in use.
//! 3. Swap: `ledger` becomes `ledger.json-era-<unix time>`, `ledger.next`
//!    becomes `ledger`.
//!
//! `--dry-run` does 1 and 2 in a scratch folder and changes nothing.

use std::path::Path;

use ses_graph::LEDGER_DIR;
use ses_graph::migrate::{copy_convert, verify};

pub fn run(data_dir: &Path, dry_run: bool) -> Result<String, String> {
    if !data_dir.join(LEDGER_DIR).exists() {
        return Err(format!(
            "no database at {}",
            data_dir.join(LEDGER_DIR).display()
        ));
    }
    let next = data_dir.join("ledger.next");
    if next.exists() {
        // Left by a run that stopped part way; it was never in use.
        std::fs::remove_dir_all(&next)
            .map_err(|e| format!("cannot clear {}: {e}", next.display()))?;
    }
    std::fs::create_dir_all(&next).map_err(|e| e.to_string())?;

    let spaces = crate::all_spaces();
    let converters = crate::converters();
    let moved: Vec<_> = converters.iter().map(|c| c.space).collect();
    let report = copy_convert(data_dir, &next, &spaces, &converters).map_err(|e| {
        let _ = std::fs::remove_dir_all(&next);
        format!("migration stopped, nothing changed: {e}")
    })?;
    let problems = verify(data_dir, &next, &spaces, &moved).map_err(|e| e.to_string())?;
    if !problems.is_empty() {
        let _ = std::fs::remove_dir_all(&next);
        return Err(format!(
            "the copy did not match the original, nothing changed:\n  {}",
            problems.join("\n  ")
        ));
    }
    let mut out = format!("{report}verified: every node, version and relationship matches.\n");
    // Anything still JSON anywhere (a space with no converter)?
    {
        use ses_ports::Graph as _;
        let g = ses_graph::GraphDb::open(&next).map_err(|e| e.to_string())?;
        g.declare(&spaces).map_err(|e| e.to_string())?;
        let left = ses_graph::migrate::json_left(&g, &spaces).map_err(|e| e.to_string())?;
        if left.is_empty() {
            out.push_str("JSON left in the new database: none.\n");
        } else {
            let list: Vec<String> = left
                .iter()
                .map(|(s, n)| format!("{} ({n})", s.name))
                .collect();
            out.push_str(&format!(
                "JSON left in the new database: {}\n",
                list.join(", ")
            ));
        }
    }
    if dry_run {
        std::fs::remove_dir_all(&next).map_err(|e| e.to_string())?;
        out.push_str("dry run: nothing changed.\n");
        return Ok(out);
    }
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let backup = data_dir.join(format!("ledger.json-era-{stamp}"));
    std::fs::rename(data_dir.join(LEDGER_DIR), &backup)
        .map_err(|e| format!("cannot move the old database aside: {e}"))?;
    std::fs::rename(next.join(LEDGER_DIR), data_dir.join(LEDGER_DIR)).map_err(|e| {
        // Put the original back so the server still starts.
        let _ = std::fs::rename(&backup, data_dir.join(LEDGER_DIR));
        format!("cannot move the new database in (the original is back in place): {e}")
    })?;
    let _ = std::fs::remove_dir_all(&next);
    out.push_str(&format!(
        "done. The old database is kept at {}; delete it once you are happy.\n",
        backup.display()
    ));
    Ok(out)
}
