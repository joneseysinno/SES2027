//! Guardrail for ADR 0036: JSON is never a store in SES.
//!
//! The JSON door in the graph port (`Op::put_json`, `get_json`,
//! `get_json_versioned`, `list_json`) is being removed suite by suite. Until
//! it is gone, every file that still calls it is listed with its count in
//! `json-store-allowlist.txt`. This test fails when:
//!
//! * a file not on the list starts calling it (store a CBOR record, tags and
//!   links instead: see `docs/architecture/storage.md`), or
//! * a listed file calls it more often than listed, or
//! * a listed file calls it less often: lower the number (or drop the line)
//!   so the list can only shrink.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

const CALLS: [&str; 4] = ["put_json(", "get_json(", "get_json_versioned(", "list_json"];
/// Where the methods are defined.
const DEFINED_IN: &str = "crates/ses-ports/src/graph.rs";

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

fn count(text: &str) -> usize {
    text.lines()
        .filter(|l| !l.trim_start().starts_with("//"))
        .map(|l| CALLS.iter().map(|c| l.matches(c).count()).sum::<usize>())
        .sum()
}

#[test]
fn no_new_json_store() {
    let root = root();
    let mut files = Vec::new();
    for top in ["crates", "suites", "calcs"] {
        walk(&root.join(top), &mut files);
    }
    let mut found = BTreeMap::new();
    for f in files {
        let rel = f.strip_prefix(&root).unwrap().to_string_lossy().replace('\\', "/");
        if rel == DEFINED_IN || rel.ends_with("tests/no_new_json_store.rs") {
            continue;
        }
        let n = count(&std::fs::read_to_string(&f).unwrap());
        if n > 0 {
            found.insert(rel, n);
        }
    }

    let list = std::fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("json-store-allowlist.txt"),
    )
    .unwrap();
    let allowed: BTreeMap<String, usize> = list
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(|l| {
            let (path, n) = l.rsplit_once(' ').expect("`<path> <count>`");
            (path.trim().to_string(), n.parse().expect("count"))
        })
        .collect();

    let mut problems = Vec::new();
    for (path, n) in &found {
        match allowed.get(path) {
            None => problems.push(format!(
                "{path}: {n} new JSON store call(s). Store a CBOR record with links and tags instead (ADR 0036)."
            )),
            Some(a) if n > a => problems.push(format!(
                "{path}: {n} JSON store calls, allow-list says {a}. Do not add more (ADR 0036)."
            )),
            Some(a) if n < a => problems.push(format!(
                "{path}: down to {n} from {a}. Lower its line in crates/ses-ports/json-store-allowlist.txt."
            )),
            _ => {}
        }
    }
    for path in allowed.keys() {
        if !found.contains_key(path) {
            problems.push(format!(
                "{path}: no JSON store calls left. Remove its line from crates/ses-ports/json-store-allowlist.txt."
            ));
        }
    }
    assert!(problems.is_empty(), "\n{}\n", problems.join("\n"));
}
