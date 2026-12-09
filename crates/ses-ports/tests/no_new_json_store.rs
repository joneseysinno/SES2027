//! Guardrail for ADR 0036: JSON is never a store in SES.
//!
//! The JSON door in the graph port (`Op::put_json`, `get_json`,
//! `get_json_versioned`, `list_json`, the JSON field `find`) is gone. This
//! test keeps it gone:
//!
//! * the graph port and `ses-graph` never turn a payload into or out of
//!   JSON (payloads are CBOR: `ses_ports::cbor`, numbered fields or keyed);
//! * nothing brings the old helpers back under their old names.
//!
//! JSON stays fine at the edges: API bodies, exports, and the `legacy`
//! converters that read old ledgers once.

use std::path::{Path, PathBuf};

const OLD_DOOR: [&str; 4] = ["put_json(", "get_json(", "get_json_versioned(", "list_json"];

/// Files that must never touch `serde_json` on a payload.
const NO_JSON: [&str; 3] = [
    "crates/ses-ports/src/graph.rs",
    "crates/ses-graph/src/lib.rs",
    "crates/ses-graph/src/catalog.rs",
];

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().unwrap()
}

fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for e in entries.flatten() {
        let p = e.path();
        let name = e.file_name();
        let name = name.to_string_lossy();
        if p.is_dir() {
            if name == "target" || name.starts_with('.') || name == "data" || name == "data.broken"
            {
                continue;
            }
            walk(&p, out);
        } else if name.ends_with(".rs") {
            out.push(p);
        }
    }
}

fn code_lines(text: &str) -> impl Iterator<Item = &str> {
    text.lines().filter(|l| !l.trim_start().starts_with("//"))
}

#[test]
fn the_json_door_stays_closed() {
    let root = root();
    let mut files = Vec::new();
    for top in ["crates", "suites", "calcs"] {
        walk(&root.join(top), &mut files);
    }
    let mut problems = Vec::new();
    for f in files {
        let rel = f.strip_prefix(&root).unwrap().to_string_lossy().replace('\\', "/");
        if rel.ends_with("tests/no_new_json_store.rs") {
            continue;
        }
        let text = std::fs::read_to_string(&f).unwrap();
        for l in code_lines(&text) {
            if let Some(c) = OLD_DOOR.iter().find(|c| l.contains(*c)) {
                problems.push(format!(
                    "{rel}: `{c}` is back. Store a CBOR record with links and tags (ADR 0036)."
                ));
            }
        }
        if NO_JSON.contains(&rel.as_str()) && code_lines(&text).any(|l| l.contains("serde_json")) {
            problems.push(format!("{rel}: the storage layer must not read or write JSON."));
        }
    }
    assert!(problems.is_empty(), "\n{}\n", problems.join("\n"));
}
